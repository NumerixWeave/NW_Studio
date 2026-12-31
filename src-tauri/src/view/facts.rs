//! What an index can say about a run beyond its arrays: the materials, how the elements work, and
//! whether masses count. Pictures do not need it, forces and energies do. All of it may be missing, and
//! what cannot be read is kept as a reason, so that it stops only the analysis that needs it.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

use super::index::{At, Field, NO_REGION};

/// `None` where the index says nothing.
pub type Stated<T> = Option<Result<T, String>>;

fn read<T: DeserializeOwned>(value: Value) -> Result<T, String> {
    let shown = value.to_string();
    serde_json::from_value(value).map_err(|e| format!("{e}, in {shown}"))
}

pub fn or_reason<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    from: D,
) -> Result<Stated<T>, D::Error> {
    let value = Option::<Value>::deserialize(from)?;
    Ok(value.map(read))
}

/// The same for each entry of a list.
pub fn each_or_reason<'de, T: DeserializeOwned, D: Deserializer<'de>>(
    from: D,
) -> Result<Vec<Result<T, String>>, D::Error> {
    Ok(match Value::deserialize(from)? {
        Value::Null => Vec::new(),
        Value::Array(all) => all.into_iter().map(read).collect(),
        other => vec![Err(format!("{other} is not a list"))],
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Analysis {
    /// Masses times accelerations play no part.
    Static,
    Dynamic,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Integration {
    Full,
    Reduced,
}

/// How the elements of an entry of the mesh make forces from stresses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct Formulation {
    pub integration: Option<Integration>,
    /// Forces against hourglass shapes, which the stress does not show.
    pub hourglass_control: Option<bool>,
    /// The volume change is that of the whole element.
    pub f_bar: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Law {
    Elastic,
    /// Linear elastic, with a stiffness that falls with the damage, as with a phase field.
    ElasticWithDamage,
    /// Linear elastic, with plastic flow after von Mises.
    VonMises,
    Porous,
    Hill,
    Hyperelastic,
    Other,
    #[serde(untagged)]
    Unknown(String),
}

impl Law {
    pub fn words(&self) -> &str {
        match self {
            Self::Elastic => "linear elastic",
            Self::ElasticWithDamage => "linear elastic with damage",
            Self::VonMises => "von Mises",
            Self::Porous => "porous",
            Self::Hill => "Hill",
            Self::Hyperelastic => "hyperelastic",
            Self::Other => "another one",
            Self::Unknown(name) => name,
        }
    }
}

/// The material of a region. A mark that is left out means no.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Material {
    /// The number in `element_region`. Without it the material is that of the whole mesh.
    pub region: Option<i64>,
    pub name: Option<String>,
    pub density: Option<f64>,
    pub density_unit: Option<String>,
    pub youngs_modulus: Option<f64>,
    pub modulus_unit: Option<String>,
    pub poissons_ratio: Option<f64>,
    pub law: Option<Law>,
    pub is_anisotropic: Option<bool>,
    /// A constant differs from point to point, or changes with temperature.
    pub is_variable: Option<bool>,
    /// The pressure follows an equation of state.
    pub has_equation_of_state: Option<bool>,
    pub has_damage: Option<bool>,
    /// The middle of the yield surface moves (back stress).
    pub has_kinematic_hardening: Option<bool>,
    /// What the solver calls it, where that does not settle the law or Studio does not know it well.
    #[serde(skip)]
    pub kind: Option<String>,
    /// Of a phase field, as the case names it.
    #[serde(skip)]
    pub toughness: Vec<Toughness>,
    /// That of the material in the case. Regions with the same one are of one material.
    #[serde(skip)]
    pub number: Option<i64>,
}

/// The energy that a crack takes up for each new area, in the units of the run.
#[derive(Debug, Clone, PartialEq)]
pub struct Toughness {
    /// The phase field, and its model as "AT2".
    pub field: String,
    pub model: Option<String>,
    pub value: f64,
    /// Over which the field falls off beside the crack, in the unit of the mesh.
    pub length: Option<f64>,
}

impl Material {
    /// Replace what the other one names. A number brings its unit, also when that is not known.
    pub fn take(&mut self, new: &Self) {
        if new.density.is_some() {
            self.density = new.density;
            self.density_unit = new.density_unit.clone();
        }
        if new.youngs_modulus.is_some() {
            self.youngs_modulus = new.youngs_modulus;
            self.modulus_unit = new.modulus_unit.clone();
        }
        let marks = [
            (&mut self.is_anisotropic, new.is_anisotropic),
            (&mut self.is_variable, new.is_variable),
            (&mut self.has_equation_of_state, new.has_equation_of_state),
            (&mut self.has_damage, new.has_damage),
            (
                &mut self.has_kinematic_hardening,
                new.has_kinematic_hardening,
            ),
        ];
        for (own, new) in marks {
            *own = new.or(*own);
        }
        self.poissons_ratio = new.poissons_ratio.or(self.poissons_ratio);
        self.law = new.law.clone().or(self.law.take());
        self.name = new.name.clone().or(self.name.take());
        self.kind = new.kind.clone().or(self.kind.take());
        self.number = new.number.or(self.number);
        if !new.toughness.is_empty() {
            self.toughness = new.toughness.clone();
        }
    }

    pub fn check_density(&self) -> Result<(), String> {
        possible("density", self.density, |x| x > 0.)
    }

    pub fn check_elastic(&self) -> Result<(), String> {
        possible("Young's modulus", self.youngs_modulus, is_modulus)?;
        possible("Poisson's ratio", self.poissons_ratio, is_ratio)
    }

    /// Each region has one material.
    pub fn check_regions(all: &[&Self]) -> Result<(), String> {
        for (number, material) in all.iter().enumerate() {
            let is_same = |other: &&Self| other.region == material.region;
            if all[..number].iter().any(is_same) || (material.region.is_none() && all.len() > 1) {
                return Err("The materials do not say clearly which region each is for.".into());
            }
        }
        Ok(())
    }
}

/// An entry of `regions`, as the solvers of NumerixWeave write it. They leave out what they do not say,
/// and never name a unit.
#[derive(Debug, Clone, Deserialize)]
pub struct Region {
    /// The number in `element_region`. Without it the entry is for the whole mesh.
    id: Option<i64>,
    name: Option<String>,
    /// The number of its material, which other regions can have too.
    material: Option<Value>,
    kind: Option<String>,
    model: Option<String>,
    density: Option<f64>,
    #[serde(rename = "E")]
    youngs_modulus: Option<f64>,
    #[serde(rename = "nu")]
    poissons_ratio: Option<f64>,
    /// By the phase field that it belongs to.
    damage: Option<Map<String, Value>>,
    /// Of an elastic-plastic material: whether the pressure follows an equation of state. Solvers of
    /// earlier versions leave out this key and the next one.
    #[serde(rename = "eos")]
    has_equation_of_state: Option<bool>,
    /// The yield surface.
    criterion: Option<String>,
    /// How the plastic strain is computed, where the case names it.
    behaviour: Option<String>,
}

const VON_MISES: &str = "von Mises";
/// The plain return to the surface of von Mises, which is taken also when a case names nothing.
const RADIAL_RETURN: &str = "J2RadialReturn";

impl Region {
    /// `None` when the solver does not say enough. The equation of state is a mark of its own, which stops
    /// the analyses that it matters to.
    fn elastic_plastic(&self) -> Option<Law> {
        let criterion = self.criterion.as_deref();
        let is_plain = self
            .behaviour
            .as_deref()
            .is_none_or(|name| name == RADIAL_RETURN);
        self.has_equation_of_state?;
        match criterion? == VON_MISES && is_plain {
            true => Some(Law::VonMises),
            false => Some(Law::Other),
        }
    }
}

impl From<Region> for Material {
    fn from(of: Region) -> Self {
        // Both constants are there only for isotropic elasticity.
        let is_isotropic = of.youngs_modulus.is_some() && of.poissons_ratio.is_some();
        let law = match (of.kind.as_deref(), of.model.as_deref()) {
            (Some("elastic"), Some("Elastic")) if is_isotropic => Some(Law::Elastic),
            (Some("hyperelastic"), _) => Some(Law::Hyperelastic),
            (Some("porous plastic (GTN)"), _) => Some(Law::Porous),
            (Some("finite-strain plastic"), _) => Some(Law::Other),
            (Some("elastic-plastic"), _) if is_isotropic => of.elastic_plastic(),
            // A law of the user can be anything.
            _ => None,
        };
        let criterion = of.criterion.filter(|name| name != VON_MISES);
        let behaviour = of.behaviour.filter(|name| name != RADIAL_RETURN);
        let kind = [
            of.kind,
            of.model,
            criterion.map(|name| format!("yield surface {name}")),
            behaviour.map(|name| format!("behaviour {name}")),
        ];
        let kind = kind.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let is_open = matches!(law, None | Some(Law::Other));
        let fields = of.damage.iter().flatten();
        let toughness = fields.filter_map(|(field, own)| {
            let value = own.get("Gc")?.as_f64()?;
            Some(Toughness {
                field: field.clone(),
                model: own.get("model").and_then(Value::as_str).map(String::from),
                value,
                length: (own.get("length").and_then(Value::as_f64)).filter(|x| *x > 0.),
            })
            .filter(|_| value > 0.)
        });
        let toughness = toughness.collect();
        Self {
            region: of.id,
            name: of.name,
            density: of.density,
            density_unit: None,
            youngs_modulus: of.youngs_modulus,
            modulus_unit: None,
            poissons_ratio: of.poissons_ratio,
            kind: Some(kind).filter(|kind| is_open && !kind.is_empty()),
            law,
            is_anisotropic: None,
            is_variable: None,
            has_equation_of_state: of.has_equation_of_state,
            has_damage: of.damage.map(|fields| !fields.is_empty()),
            toughness,
            number: of.material.as_ref().and_then(Value::as_i64),
            has_kinematic_hardening: None,
        }
    }
}

/// An index can have materials in the words of Studio and regions in those of a solver. What only one of
/// them says counts. Where they say two different things, neither does.
pub fn with_regions(
    mut own: Vec<Result<Material, String>>,
    regions: Vec<Result<Material, String>>,
) -> Vec<Result<Material, String>> {
    for new in regions {
        let Ok(said) = &new else {
            own.push(new);
            continue;
        };
        let is_same = |one: &&mut Result<Material, String>| {
            one.as_ref().is_ok_and(|one| one.region == said.region)
        };
        let Some(known) = own.iter_mut().find(is_same) else {
            own.push(new);
            continue;
        };
        if let Ok(material) = known {
            let differs = |a: Option<f64>, b: Option<f64>| a.zip(b).is_some_and(|(a, b)| a != b);
            let laws = material.law.as_ref().zip(said.law.as_ref());
            let marks = material.has_damage.zip(said.has_damage);
            let what = match () {
                () if differs(material.density, said.density) => "density",
                () if differs(material.youngs_modulus, said.youngs_modulus) => "Young's modulus",
                () if differs(material.poissons_ratio, said.poissons_ratio) => "Poisson's ratio",
                () if laws.is_some_and(|(a, b)| a != b) => "law",
                () if marks.is_some_and(|(a, b)| a != b) => "damage",
                () => {
                    let mut both = said.clone();
                    both.take(material);
                    *material = both;
                    continue;
                }
            };
            let of = region_words(said.region.unwrap_or(NO_REGION), said.name.as_deref());
            let of = if said.region.is_some() {
                &of
            } else {
                "the mesh"
            };
            *known = Err(format!(
                "its index says two different things about the {what} of {of}"
            ));
        }
    }
    own
}

/// As "region 2 \"steel\"". A solver names a region that has no name by its number.
pub fn region_words(region: i64, name: Option<&str>) -> String {
    match name.filter(|name| **name != region.to_string()) {
        _ if region == NO_REGION => "the elements without a region".into(),
        Some(name) => format!("region {region} {name:?}"),
        None => format!("region {region}"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Deformation {
    Small,
    Large,
}

/// What `run` says about all elements, as the solvers of NumerixWeave write it.
#[derive(Debug, Clone, Default)]
pub struct RunFacts {
    pub analysis: Stated<Analysis>,
    pub deformation: Option<Deformation>,
    pub formulation: Stated<Formulation>,
}

impl RunFacts {
    pub fn read(of: &Map<String, Value>) -> Self {
        let value = |key: &str| of.get(key).filter(|value| !value.is_null()).cloned();
        // By the name of the method.
        let control = value("hourglass_control").map(|value| match value.as_str() {
            Some(method) => Ok(method != "none"),
            None => read::<bool>(value),
        });
        let f_bar = value("f_bar").map(read::<bool>);
        let formulation = match (control.transpose(), f_bar.transpose()) {
            (Ok(None), Ok(None)) => None,
            (Ok(hourglass_control), Ok(f_bar)) => Some(Ok(Formulation {
                integration: None,
                hourglass_control,
                f_bar,
            })),
            (Err(reason), _) | (_, Err(reason)) => Some(Err(reason)),
        };
        Self {
            analysis: value("analysis").map(read),
            deformation: value("deformation").and_then(|value| read(value).ok()),
            formulation,
        }
    }
}

/// What two places of an index say about the same.
pub fn agreed<T: PartialEq>(one: Stated<T>, other: Stated<T>, what: &str) -> Stated<T> {
    match (one, other) {
        (Some(Ok(one)), Some(Ok(other))) if one != other => Some(Err(format!(
            "its index says two different things about {what}"
        ))),
        (Some(one), _) => Some(one),
        (None, other) => other,
    }
}

impl Formulation {
    /// With what is said about all elements of the run.
    pub fn with(own: Stated<Self>, run: &Stated<Self>) -> Stated<Self> {
        let (Some(Ok(own)), Some(Ok(run))) = (&own, run) else {
            return own.or_else(|| run.clone());
        };
        let differs = |a: Option<bool>, b: Option<bool>| a.zip(b).is_some_and(|(a, b)| a != b);
        if differs(own.hourglass_control, run.hourglass_control) || differs(own.f_bar, run.f_bar) {
            let reason = "its index says two different things about F-bar or hourglass control";
            return Some(Err(reason.into()));
        }
        Some(Ok(Self {
            integration: own.integration,
            hourglass_control: own.hourglass_control.or(run.hourglass_control),
            f_bar: own.f_bar.or(run.f_bar),
        }))
    }
}

pub fn is_modulus(x: f64) -> bool {
    x.is_finite() && x > 0.
}

pub fn is_ratio(x: f64) -> bool {
    x > -1. && x < 0.5
}

fn possible(name: &str, value: Option<f64>, is_it: fn(f64) -> bool) -> Result<(), String> {
    match value {
        Some(x) if !x.is_finite() || !is_it(x) => Err(format!(
            "A material has the {name} {x}, which Studio cannot use."
        )),
        _ => Ok(()),
    }
}

pub const STRESS: &str = "stress";
pub const DISPLACEMENT: &str = "displacement";
pub const VELOCITY: &str = "velocity";
pub const ACCELERATION: &str = "acceleration";
/// What the elements need at each node to hold their stress: the integral of the slopes of the shape
/// functions times the stress. At a support of a static run it is the force of the support on the body.
pub const INTERNAL_FORCE: &str = "internal_force";
pub const NODAL_MASS: &str = "nodal_mass";
pub const PLASTIC_STRAIN: &str = "equivalent_plastic_strain";

/// The work of the stress since the start, elastic and plastic, for each volume of the body before any
/// displacement.
pub const WORK_DENSITY: &str = "work_density";
/// The plastic part of it: the Mises stress times the growth of the equivalent plastic strain.
pub const PLASTIC_WORK_DENSITY: &str = "plastic_work_density";

/// Every quantity that an analysis asks for.
pub const QUANTITIES: [&str; 9] = [
    STRESS,
    DISPLACEMENT,
    VELOCITY,
    ACCELERATION,
    INTERNAL_FORCE,
    NODAL_MASS,
    PLASTIC_STRAIN,
    WORK_DENSITY,
    PLASTIC_WORK_DENSITY,
];

/// Where a quantity is, how many numbers it has there, and both in words.
pub fn wanted(quantity: &str) -> (At, usize, &'static str) {
    match quantity {
        DISPLACEMENT | VELOCITY | ACCELERATION | INTERNAL_FORCE => {
            (At::Node, 3, "three real numbers, x, y and z, at each node")
        }
        NODAL_MASS => (At::Node, 1, "one real number at each node"),
        PLASTIC_STRAIN | WORK_DENSITY | PLASTIC_WORK_DENSITY => {
            (At::Point, 1, "one real number at each integration point")
        }
        _ => (
            At::Point,
            6,
            "six or nine real numbers at each integration point",
        ),
    }
}

/// Whether a field can be the quantity that it is named. A stress is looked at where it is used.
pub fn check_quantity(quantity: &str, name: &str, field: &Field) -> Result<(), String> {
    if quantity == STRESS {
        return Ok(());
    }
    let (at, width, wanted) = wanted(quantity);
    let is_in_order = width == 1
        || field.components.is_empty()
        || field
            .components
            .iter()
            .map(String::as_str)
            .eq(["x", "y", "z"]);
    match field.at == at && field.width() == width && !field.values.dtype.is_whole() && is_in_order
    {
        true => Ok(()),
        false => Err(format!(
            "The field {name:?} is named as {}, but does not have {wanted}.",
            quantity.replace('_', " ")
        )),
    }
}
